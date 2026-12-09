function draw(t) {
  const flash=Math.max(0,Math.sin(t*.93)-.975)*36;
  clear("#14192d");
  rect(-5,-5,330,152,{linear:[0,0,0,1],stops:flash>.6?["#726d92","#787c9a","#a69db0"]:["#17213d","#3c4166","#805c78"]});
  for(let j=0;j<21;j++) {
    const x=j*16-4,h=18+(j*37)%48;
    rect(x,112-h,18,h+4,j%2?"#42405b":"#46425e");
    if(j%4===0)line(x+8,110-h,x+8,97-h,"#45415e",1);
  }
  for(let i=0;i<9;i++){
    const x=i*39-10,w=28+(i*3)%10,h=35+(i*47)%55,y=130-h;
    rect(x,y,w,h+2,"#23293e");
    poly([[x,y+1],[x+w-7,y+1],[x+w-7,131],[x,131]],i%2?"#33384d":"#434057");
    rect(x-1,y-2,w+2,3,"#64617c");
    rect(x+w-6,y+2,5,h-1,"#25283d");
    const windowRows=Math.floor((h-7)/10);
    bitmap(x+4,y+5,18,windowRows*10,(xx,yy)=>{
      const col=Math.floor(xx/7),row=Math.floor(yy/10),u=xx%7,v=yy%10;
      if(u>=4 || v>=6) return null;
      if((i*19+col*5+row*11)%7<=1) return 0x545872;
      if(v===3) return 0x787079;
      if(u<2 && v<2) return i%3?0xffe0a0:0xd2ded3;
      return i%3?0xe5ab74:0x92c1c2;
    });
  }
  rect(-4,130,328,54,{linear:[0,0,0,1],stops:["#383948","#253447","#29354d","#182538"]});
  line(0,130,320,130,"#707582",1);
  for(let i=0;i<95;i++){
    const j=i%9, y=133+(i*17)%43, x=j*39+3+Math.sin(t*2+i)*2+(i*7)%16;
    line(x,y,x+2+(i*13)%11,y,["#a98272","#786577","#4e7181","#cab186","#605a70"][i%5],1);
  }
  for(const x of [22,201]){
    rect(x,99,2,34,"#252738");line(x-4,98,x+4,98,"#292a3e",2);
    rect(x-2,99,5,6,"#f4c38a");rect(x-1,100,2,3,"#ffe6ae");
  }
  if(flash>.55)poly([[236,0],[221,22],[228,20],[211,43],[234,16],[228,17]],"#efe4dc");
  for(let i=0;i<64;i++){
    const speed=46+(i%4)*11;
    const y=(i*41+t*speed)%192-9, x=((i*67-t*speed*.29)%332+332)%332-5;
    line(x,y,x-2,y+6,i%5?"#718299":"#b0babe",1);
  }
}
