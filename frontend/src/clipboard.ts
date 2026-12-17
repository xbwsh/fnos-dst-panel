// Embedded desktops and plain HTTP LAN pages may not expose the Clipboard API.
export async function copyText(text:string){
  try{
    await navigator.clipboard.writeText(text)
    return true
  }catch{
    const input=document.createElement('textarea')
    input.value=text
    input.readOnly=true
    input.className='copy-source'
    const previous=document.activeElement
    document.body.append(input)
    try{
      input.select()
      return document.execCommand('copy')
    }catch{return false}
    finally{
      input.remove()
      if(previous instanceof HTMLElement)previous.focus({preventScroll:true})
    }
  }
}
